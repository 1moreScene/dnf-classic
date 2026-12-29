//! CNRDUdpModule 与 RelayModule 的会话适配；网络槽位与游戏对象身份分别维护。
use crate::{
    Reader,
    nudp::{Block, NUDPCore, PeerMessage},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, VecDeque},
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, SocketAddrV4, ToSocketAddrs, UdpSocket},
};

/// 传输阶段和席位来自 NUDPCore 的真实收件队列，不能由应用操作码或 actor_id 推测。
#[derive(Default)]
pub struct PeerInbox(Vec<(bool, u8, u16, PeerMessage)>);

impl PeerInbox {
    /// 空轮询无需唤醒主线程。
    pub fn is_empty(&self) -> bool { self.0.is_empty() }

    /// 同一场景轮次内可能发生多个套接字轮询，仍然只有一个单包阶段和一个聚合阶段。
    pub fn append(&mut self, mut more: Self) { self.0.append(&mut more.0); }

    /// BE19A0、BE1A90 均从最低有效席位重新取包，同席多次读取和段内顺序稳定。
    pub fn ordered(mut self) -> impl Iterator<Item=(u16, PeerMessage)> {
        if !self.0.iter().map(|r| (r.0, r.1)).is_sorted() {
            self.0.sort_by_key(|r| (r.0, r.1));
        }
        self.0.into_iter().map(|(_, _, sender, message)| (sender, message))
    }
}

pub const PARTY_IPINFO: u16 = 11;
pub const SET_IP: u16 = 2;
pub const RELAY_CAPACITY: usize = 51199;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PeerAddress {
    pub actor_id: u16,
    pub inner_ip: Ipv4Addr,
    pub outer_ip: Ipv4Addr,
    pub port: u16,
    pub account: u32,
    pub nat: u8,
    pub mtu: u32,
    pub stamina: u8,
}
impl PeerAddress {
    /// 原 PARTY_IPINFO 每行二十二字节，IP 保留 Winsock 字节顺序、端口为网络字节序。
    pub fn parse(body: &[u8]) -> Result<Vec<Self>> {
        let mut reader = Reader::new(body);
        let count = reader.u8()?;
        let mut result = Vec::new();
        for _ in 0..count {
            let actor_id = reader.u16()?;
            let inner_ip = Ipv4Addr::from(<[u8; 4]>::try_from(reader.take(4)?)?);
            let outer_ip = Ipv4Addr::from(<[u8; 4]>::try_from(reader.take(4)?)?);
            let port = reader.u16()?.swap_bytes();
            let account = reader.u32()?;
            let nat = reader.u8()?;
            let mtu = reader.u32()?;
            let stamina = reader.u8()?;
            ensure!(
                !result.iter().any(|old: &Self| old.actor_id == actor_id),
                "duplicate peer actor"
            );
            ensure!(
                (1..=4).contains(&nat) && port != 0 && account != 0 && mtu != 0,
                "invalid peer address"
            );
            result.push(Self {
                actor_id,
                inner_ip,
                outer_ip,
                port,
                account,
                nat,
                mtu,
                stamina,
            });
        }
        reader.finish()?;
        Ok(result)
    }
    /// 写出原地址行，供实际频道服务和独立回归共用。
    pub fn body(rows: &[Self]) -> Result<Vec<u8>> {
        let mut body = vec![rows.len().try_into()?];
        for row in rows {
            body.extend(row.actor_id.to_le_bytes());
            body.extend(row.inner_ip.octets());
            body.extend(row.outer_ip.octets());
            body.extend(row.port.to_be_bytes());
            body.extend(row.account.to_le_bytes());
            body.push(row.nat);
            body.extend(row.mtu.to_le_bytes());
            body.push(row.stamina);
        }
        Ok(body)
    }
}
#[derive(Clone)]
pub struct PeerConfig {
    pub access: Option<crate::tls::RelayAccess>,
    pub account: u32,
    pub relay: SocketAddr,
    pub nat: [SocketAddr; 2],
    pub nat_hosts: Vec<[SocketAddr; 2]>,
}
impl PeerConfig {
    /// 原 CHANNELINFO 的 NAT 主机列表，LOGIN_OK 的账号和中继地址；不从频道端口猜测端点。
    pub fn parse(channel: &[u8], login: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(channel);
        crate::channel::ChannelInfo::read(&mut reader)?;
        let count = reader.u32()?;
        ensure!((1..=64).contains(&count), "NAT host list outside bounds");
        let mut hosts = Vec::new();
        for _ in 0..count {
            hosts.push(reader.string(64)?);
        }
        let ports = [u16::try_from(reader.u32()?)?, u16::try_from(reader.u32()?)?];
        reader.finish()?;
        let mut reader = Reader::new(login);
        ensure!(reader.u8()? == 1, "login rejected");
        reader.take(5)?;
        let account = reader.u32()?;
        let host = reader.string(64)?;
        let port = u16::try_from(reader.u32()?)?;
        reader.u32()?;
        reader.take(8)?;
        reader.finish()?;
        ensure!(
            account != 0 && port != 0 && ports.iter().all(|port| *port != 0),
            "peer service configuration missing"
        );
        let relay = resolve(&host, port)?;
        // 同一主机的两次探测必须命中同一 IP。单个不可解析的备选项不应阻止其它主机。
        let nat_hosts: Vec<_> = hosts
            .iter()
            .filter_map(|host| {
                let first = resolve(host, ports[0]).ok()?;
                Some([first, SocketAddr::new(first.ip(), ports[1])])
            })
            .collect();
        let nat = *nat_hosts.first().context("no usable NAT IPv4 host")?;
        Ok(Self {
            access: None,
            account,
            relay,
            nat,
            nat_hosts,
        })
    }
}
/// 只接受原 IPv4 传输，域名由实际频道配置解析。
fn resolve(host: &str, port: u16) -> Result<SocketAddr> {
    (host, port)
        .to_socket_addrs()?
        .find(SocketAddr::is_ipv4)
        .context("peer IPv4 address missing")
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RelayPacket {
    pub kind: u16,
    pub source: u32,
    pub target: u32,
    pub blocks: Vec<u8>,
}
impl RelayPacket {
    /// 原 BDF9B0 注册、BDFDA0 发送与 BE2CD0 剥离的十二字节中继头。
    pub fn encode(&self) -> Result<Vec<u8>> {
        let length = 12 + self.blocks.len();
        ensure!(
            length <= RELAY_CAPACITY,
            "relay frame exceeds queue capacity"
        );
        let mut bytes = Vec::with_capacity(length);
        bytes.extend(self.kind.to_le_bytes());
        bytes.extend(u16::try_from(length)?.to_le_bytes());
        bytes.extend(self.source.to_le_bytes());
        bytes.extend(self.target.to_le_bytes());
        bytes.extend(&self.blocks);
        Ok(bytes)
    }
    /// TCP 半帧保留在连接缓冲；完整头与正文才从队列移除。
    pub fn take(input: &mut Vec<u8>) -> Result<Option<Self>> {
        if input.len() < 4 {
            return Ok(None);
        }
        let length = usize::from(u16::from_le_bytes(input[2..4].try_into()?));
        ensure!(
            (12..=RELAY_CAPACITY).contains(&length),
            "relay frame length outside bounds"
        );
        if input.len() < length {
            return Ok(None);
        }
        let mut reader = Reader::new(&input[..length]);
        let kind = reader.u16()?;
        reader.u16()?;
        let source = reader.u32()?;
        let target = reader.u32()?;
        let blocks = reader.take(length - 12)?.to_vec();
        input.drain(..length);
        Ok(Some(Self {
            kind,
            source,
            target,
            blocks,
        }))
    }
}

struct RelayConnection {
    stream: crate::tls::ClientStream,
    input: Vec<u8>,
    output: VecDeque<u8>,
}
impl RelayConnection {
    /// 连接后先注册已认证账号；注册与数据写入共用同一有序缓冲。
    fn connect(config: &PeerConfig) -> Result<Self> {
        let stream = config
            .access
            .as_ref()
            .context("missing relay authorization")?
            .open(config.relay)?;
        let output = RelayPacket {
            kind: 0,
            source: config.account,
            target: config.account,
            blocks: Vec::new(),
        }
        .encode()?
        .into();
        Ok(Self {
            stream,
            input: Vec::new(),
            output,
        })
    }
    /// 原中继队列容量用尽时丢包，可靠层仍持有未确认包并负责后续重发。
    fn queue(&mut self, packet: RelayPacket) -> Result<()> {
        let bytes = packet.encode()?;
        if self.output.len() + bytes.len() <= RELAY_CAPACITY {
            self.output.extend(bytes);
        }
        Ok(())
    }
    /// 单线程轮询处理短读、短写、粘包和断开，不把 read_exact 超时当成完整包。
    fn poll(&mut self) -> Result<Vec<RelayPacket>> {
        while !self.output.is_empty() {
            let (bytes, _) = self.output.as_slices();
            match self.stream.write(bytes) {
                Ok(0) => anyhow::bail!("relay closed while sending"),
                Ok(count) => {
                    self.output.drain(..count);
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(error) => return Err(error.into()),
            }
        }
        let mut bytes = [0; 8192];
        let mut result = Vec::new();
        for _ in 0..256 {
            match self.stream.read(&mut bytes) {
                // 对端半关闭不撤销此前已收齐的最后一批帧。
                Ok(0) if !result.is_empty() => break,
                Ok(0) => anyhow::bail!("relay connection closed"),
                Ok(count) => self.input.extend_from_slice(&bytes[..count]),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(error) => return Err(error.into()),
            }
            while let Some(packet) = RelayPacket::take(&mut self.input)? {
                result.push(packet);
            }
        }
        Ok(result)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Route {
    Inner,
    Outer,
    Relay,
}
struct Connection {
    address: PeerAddress,
    route: Option<Route>,
    ready: bool,
    checked_ms: u32,
    // 调试队列属于实际连接。换席、换地址或重新选角时随可靠序号一起释放。
    #[cfg(debug_assertions)]
    delayed: VecDeque<(u32, Vec<u8>)>,
}
/// 正式会话的套接字所有者，退出角色清理成员，退出频道释放 UDP 和中继。
pub struct PeerNetwork {
    config: PeerConfig,
    udp: UdpSocket,
    inner_ip: Ipv4Addr,
    mtu: Option<u32>,
    mtu_probe: Option<(u8, std::thread::JoinHandle<u32>)>,
    relay: Option<RelayConnection>,
    relay_connecting: Option<std::thread::JoinHandle<Result<RelayConnection>>>,
    relay_attempt_ms: Option<u32>,
    now_ms: u32,
    core: Option<NUDPCore>,
    connections: BTreeMap<u8, Connection>,
    addresses: Vec<PeerAddress>,
    members: [Option<u16>; 8],
    actor_id: Option<u16>,
    party_id: Option<u16>,
    pvp_room: Option<u16>,
    #[cfg(debug_assertions)]
    pvp_started: bool,
    #[cfg(debug_assertions)]
    pvp_delay_ms: u32,
    nat_stage: u8,
    nat_host_index: usize,
    nat_sent_ms: Option<u32>,
    nat_tries: u8,
    outer: Option<SocketAddrV4>,
    registered: Option<Vec<u8>>,
    pub rejected_packets: u64,
}
impl PeerNetwork {
    /// 只读报告真实套接字，测试和频道地址登记不得为 UDP 另开接收端口。
    pub fn local_addr(&self) -> Result<SocketAddr> {
        Ok(self.udp.local_addr()?)
    }
    /// 报告原检查阶段选定的实际路由及可靠未确认数，不以发包调用成功冒充对端消费。
    pub fn inspect(&self) -> serde_json::Value {
        serde_json::json!({"local_slot":self.core.as_ref().map(|core|core.local_slot),"pending":self.core.as_ref().map_or(0,NUDPCore::pending),"peers":self.connections.iter().map(|(slot,peer)|serde_json::json!({"slot":slot,"actor_id":peer.address.actor_id,"ready":peer.ready,"route":peer.route.map(|route|match route {Route::Inner=>"inner",Route::Outer=>"outer",Route::Relay=>"relay"})})).collect::<Vec<_>>(),"rejected":self.rejected_packets})
    }
    /// 使用频道实际本地 IPv4 建立同一 UDP 套接字，NAT 探测和战斗收发不更换端口。
    pub fn connect(config: PeerConfig, inner_ip: Ipv4Addr) -> Result<Self> {
        let udp = UdpSocket::bind((inner_ip, 0))?;
        udp.set_nonblocking(true)?;
        Ok(Self {
            config,
            udp,
            inner_ip,
            mtu: None,
            mtu_probe: None,
            relay: None,
            relay_connecting: None,
            relay_attempt_ms: None,
            now_ms: 0,
            core: None,
            connections: BTreeMap::new(),
            addresses: Vec::new(),
            members: [None; 8],
            actor_id: None,
            party_id: None,
            pvp_room: None,
            #[cfg(debug_assertions)]
            pvp_started: false,
            #[cfg(debug_assertions)]
            pvp_delay_ms: 0,
            nat_stage: 0,
            nat_host_index: 0,
            nat_sent_ms: None,
            nat_tries: 0,
            outer: None,
            registered: None,
            rejected_packets: 0,
        })
    }
    /// 角色切换清理所有旧对端及消息；NAT 和账号中继属于当前频道认证连接。
    pub fn select(&mut self, actor_id: Option<u16>) {
        // TCP 缓冲可能含旧角色的半帧，不能在原字节流中间清空再拼接新角色的数据。
        if self.actor_id != actor_id {
            self.relay = None;
            self.relay_connecting = None;
            self.relay_attempt_ms = None;
        }
        self.actor_id = actor_id;
        #[cfg(debug_assertions)]
        {
            self.pvp_started = false;
        }
        self.pvp_room = None;
        self.party_id = None;
        self.members = [None; 8];
        self.addresses.clear();
        self.connections.clear();
        self.core = None;
    }
    /// 先到达 PARTY_IPINFO 时缓存地址；后到达的成员槽位才决定 NUDP sender 字节。
    pub fn notification(&mut self, opcode: u16, body: &[u8]) -> Result<()> {
        match opcode {
            #[cfg(debug_assertions)]
            crate::pvp::START | crate::pvp::RESULT if self.pvp_room.is_some() => {
                self.pvp_started = opcode == crate::pvp::START;
                return Ok(());
            }
            #[cfg(debug_assertions)]
            crate::pvp::PVP_ROOM_STATE if self.pvp_started => {
                // 中断比赛可能没有 47，42 回到待机也必须立即停止排队。
                let state = crate::pvp::PvpRoomState::parse(body)?;
                if Some(state.room) == self.pvp_room && state.state == 1 {
                    self.pvp_started = false;
                }
                return Ok(());
            }
            PARTY_IPINFO => self.addresses = PeerAddress::parse(body)?,
            crate::pvp::PVP_ROOMS if self.actor_id.is_some() => {
                let rooms = crate::pvp::PvpRoomInfo::parse_list(body)?;
                let local = self.actor_id.unwrap();
                if let Some(room) = rooms.iter().find(|room|room.seat(local).is_some()) {
                    let slots = std::array::from_fn(|i| {
                        let actor = room.seats.changes[i].actor;
                        (actor != crate::pvp::EMPTY).then_some(actor)
                    });
                    Self::validate_members(&slots)?;
                    #[cfg(debug_assertions)]
                    if self.pvp_room != Some(room.state.room) || room.state.state == 1 {
                        self.pvp_started = false;
                    }
                    self.pvp_room=Some(room.state.room);
                    self.members=slots;
                } else if self.pvp_room.take().is_some() {
                    self.members=[None;8];
                    self.addresses.clear();
                }
            }
            crate::pvp::PVP_SEATS if self.pvp_room.is_some() => {
                let packet=crate::pvp::PvpSeats::parse(body)?;
                if Some(packet.room)!=self.pvp_room {return Ok(());}
                let mut slots=self.members;
                for s in packet.changes { slots[usize::from(s.seat)]=(s.actor!=crate::pvp::EMPTY).then_some(s.actor); }
                Self::validate_members(&slots)?;
                if !slots.contains(&self.actor_id){
                    self.pvp_room=None;
                    self.addresses.clear();
                    slots=[None;8];
                }
                self.members=slots;
            }
            crate::party::PARTY_INFO if self.pvp_room.is_none() => {
                for row in crate::party::Update::parse(body)? {
                    if let Some((seats, _)) = row.seats
                        && self.actor_id.is_some()
                        && seats.contains(&self.actor_id)
                    {
                        self.members = [None; 8];
                        self.members[..4].copy_from_slice(&seats);
                        self.party_id = Some(row.id);
                    } else if self.party_id == Some(row.id) && matches!(row.mode, 0 | 2 | 3) {
                        self.members = [None; 8];
                        self.party_id = None;
                        self.addresses.clear();
                    }
                }
            }
            _ => return Ok(()),
        }
        #[cfg(debug_assertions)]
        if self.pvp_room.is_none() {
            self.pvp_started = false;
        }
        self.refresh_members()
    }
    /// 原传输支持八个网络槽位；组队和 PVP 所有者分别提供其原生座位顺序。
    pub fn set_members(&mut self, members: [Option<u16>; 8]) -> Result<()> {
        Self::validate_members(&members)?;
        self.members = members;
        self.refresh_members()
    }
    /// 同一对象只能对应一个发送座位，整份成员记录验证成功后再变更已有连接。
    fn validate_members(members: &[Option<u16>; 8]) -> Result<()> {
        for (slot, member) in members.iter().enumerate() {
            if let Some(actor) = member {
                ensure!(
                    *actor != u16::MAX && !members[..slot].contains(member),
                    "invalid or duplicate peer actor"
                );
            }
        }
        Ok(())
    }
    /// 复用已有连接，资料相同的通知不得重置可靠序号或丢失待确认 HP/MP。
    fn refresh_members(&mut self) -> Result<()> {
        let local = self.actor_id.and_then(|actor| {
            self.members
                .iter()
                .position(|member| *member == Some(actor))
        });
        let Some(local) = local else {
            self.core = None;
            self.connections.clear();
            return Ok(());
        };
        if self
            .core
            .as_ref()
            .is_none_or(|core| usize::from(core.local_slot) != local)
        {
            self.core = Some(NUDPCore::new(local.try_into()?)?);
            self.connections.clear();
        }
        let core = self.core.as_mut().expect("local membership");
        for slot in 0..8_u8 {
            let address = self.addresses.iter().find(|address| {
                self.members[usize::from(slot)] == Some(address.actor_id)
                    && usize::from(slot) != local
            });
            if let Some(address) = address {
                if self.connections.get(&slot).is_none_or(|old| {
                    old.address.actor_id != address.actor_id
                        || old.address.account != address.account
                        || old.address.inner_ip != address.inner_ip
                        || old.address.outer_ip != address.outer_ip
                        || old.address.port != address.port
                }) {
                    core.register(slot)?;
                    self.connections.insert(
                        slot,
                        Connection {
                            address: address.clone(),
                            route: None,
                            ready: false,
                            checked_ms: 0,
                            #[cfg(debug_assertions)]
                            delayed: VecDeque::new(),
                        },
                    );
                }
                core.set_mtu(slot, self.mtu.unwrap_or(u32::MAX).min(address.mtu))?;
                self.connections
                    .get_mut(&slot)
                    .expect("registered peer")
                    .address = address.clone();
            } else {
                core.remove(slot);
                self.connections.remove(&slot);
            }
        }
        Ok(())
    }
    /// 连通状态按整份名册比较，增员时不能沿用上一组座位的检查结果。
    pub fn party_members(&self) -> [Option<u16>; 8] {
        self.members
    }

    /// 当前拓扑由 41、43 的八席表提供。决斗场没有地下城击杀归属的频道登记。
    pub fn in_pvp_room(&self) -> bool {
        self.pvp_room.is_some()
    }
    /// 每个已占用的异地座位都必须已经通过原路由检查。
    pub fn party_ready(&self) -> bool {
        self.members.iter().enumerate().all(|(slot, id)| {
            id.is_none()
                || *id == self.actor_id
                || self.connections.get(&(slot as u8)).is_some_and(|c| c.ready)
        })
    }
    /// 原类型一广播跳过自己；控制对象已写入当前值，接收方不能再回送。
    pub fn broadcast(&mut self, message: &PeerMessage, now_ms: u32) -> Result<()> {
        let slots: Vec<_> = self
            .connections
            .iter()
            .filter(|(_, peer)| peer.ready)
            .map(|(slot, _)| *slot)
            .collect();
        for slot in slots {
            self.send(slot, message, true, now_ms, None)?;
        }
        Ok(())
    }
    /// 对单个已登记槽位编码；路由检查包也复用同一原正文、序号和加密路径。
    fn send(
        &mut self,
        slot: u8,
        message: &PeerMessage,
        reliable: bool,
        now_ms: u32,
        route: Option<Route>,
    ) -> Result<()> {
        let packets = self
            .core
            .as_mut()
            .context("peer membership missing")?
            .send(slot, &message.encode(), reliable, now_ms)?;
        for packet in packets {
            self.transmit(slot, &packet, route)?;
        }
        Ok(())
    }
    /// 原 BDFB60 的五秒重连窗口；传输连接重建不能重置可靠队列或应用对象。
    fn connect_relay(&mut self) {
        // 中继连接超时不能阻塞同线程的 UDP 探测、频道命令和可靠确认。
        if let Some(task) = &self.relay_connecting {
            if !task.is_finished() {
                return;
            }
            self.relay = self
                .relay_connecting
                .take()
                .and_then(|task| task.join().ok()?.ok());
        }
        if self.relay.is_none()
            && self
                .relay_attempt_ms
                .is_none_or(|sent| self.now_ms.wrapping_sub(sent) >= 5000)
        {
            self.relay_attempt_ms = Some(self.now_ms);
            let config = self.config.clone();
            self.relay_connecting = std::thread::Builder::new()
                .spawn(move || RelayConnection::connect(&config))
                .ok();
        }
    }
    /// 原三种地址选择分别为内网、外网和 TCP 中继；中继断开只重建传输连接。
    fn transmit(&mut self, slot: u8, blocks: &[u8], route: Option<Route>) -> Result<()> {
        let peer = self.connections.get(&slot).context("peer route missing")?;
        let account = peer.address.account;
        match route.or(peer.route).unwrap_or(Route::Relay) {
            Route::Inner | Route::Outer => {
                let ip = if route.or(peer.route) == Some(Route::Inner) {
                    peer.address.inner_ip
                } else {
                    peer.address.outer_ip
                };
                self.udp.send_to(blocks, (ip, peer.address.port))?;
            }
            Route::Relay => {
                self.connect_relay();
                if self.relay.is_none() {
                    return Ok(());
                }
                self.relay
                    .as_mut()
                    .expect("connected relay")
                    .queue(RelayPacket {
                        kind: 1,
                        source: self.config.account,
                        target: account,
                        blocks: blocks.to_vec(),
                    })?;
            }
        }
        Ok(())
    }
    /// 原检查正文是自身槽位、检查阶段和地址类型；第三阶段才使用可靠发送。
    fn check(&mut self, slot: u8, stage: u8, route: Route, now_ms: u32) -> Result<()> {
        let local = self
            .core
            .as_ref()
            .context("peer membership missing")?
            .local_slot;
        let route_code = match route {
            Route::Inner => 0,
            Route::Outer => 1,
            Route::Relay => 2,
        };
        self.send(
            slot,
            &PeerMessage {
                kind: 0,
                opcode: 0,
                body: vec![local, stage, route_code],
            },
            stage == 2,
            now_ms,
            Some(route),
        )
    }
    /// 同一套接字执行原三段 NAT 检查；500 毫秒超时以及网络类型取自 93EC90/93EE80。
    fn nat_tick(&mut self, now_ms: u32) -> Result<()> {
        if self.nat_stage == 3 {
            if self
                .mtu_probe
                .as_ref()
                .is_some_and(|(_, probe)| probe.is_finished())
            {
                let (nat, probe) = self.mtu_probe.take().expect("completed MTU probe");
                let mtu = probe
                    .join()
                    .map_err(|_| anyhow::anyhow!("MTU probe failed"))?;
                self.prepare_registration(nat, mtu)?;
            }
            if self
                .nat_sent_ms
                .is_none_or(|sent| now_ms.wrapping_sub(sent) >= 10000)
            {
                self.udp.send_to(&[0], self.config.nat[1])?;
                self.nat_sent_ms = Some(now_ms);
            }
            return Ok(());
        }
        if self.nat_stage > 3 {
            return Ok(());
        }
        if self
            .nat_sent_ms
            .is_some_and(|sent| now_ms.wrapping_sub(sent) < 500)
        {
            return Ok(());
        }
        if self.nat_stage == 2 && self.nat_sent_ms.is_some() {
            self.finish_nat(4, now_ms)?;
            return Ok(());
        }
        if self.nat_tries >= 10 {
            self.nat_host_index += 1;
            if let Some(nat) = self.config.nat_hosts.get(self.nat_host_index) {
                self.config.nat = *nat;
                self.nat_stage = 0;
                self.nat_sent_ms = None;
                self.nat_tries = 0;
                self.outer = None;
            } else {
                self.nat_stage = 4;
                return Ok(());
            }
        }
        let destination = self.config.nat[usize::from(self.nat_stage == 1)];
        self.udp
            .send_to(&[if self.nat_stage == 2 { 5 } else { 1 }], destination)?;
        self.nat_sent_ms = Some(now_ms);
        self.nat_tries += 1;
        Ok(())
    }
    /// 平台 ICMP 调用可能多次等待超时，探测期间频道和对等收发必须继续。
    fn finish_nat(&mut self, nat: u8, now_ms: u32) -> Result<()> {
        let host = self.config.nat[0].ip();
        self.mtu_probe = Some((
            nat,
            std::thread::Builder::new().spawn(move || super::peer_mtu::probe(host))?,
        ));
        self.nat_stage = 3;
        self.nat_sent_ms = Some(now_ms);
        Ok(())
    }
    /// SET_IP 的变长尾字符串在当前入口为空；MTU 采用原平台探测函数的结果。
    fn prepare_registration(&mut self, nat: u8, mtu: u32) -> Result<()> {
        let outer = self.outer.context("NAT primary reply missing")?;
        let mut body = vec![nat];
        body.extend(self.inner_ip.octets());
        body.extend(outer.ip().octets());
        body.extend(outer.port().to_be_bytes());
        self.mtu = Some(mtu);
        if let Some(core) = self.core.as_mut() {
            for (slot, peer) in &self.connections {
                core.set_mtu(*slot, mtu.min(peer.address.mtu))?;
            }
        }
        body.extend(mtu.to_le_bytes());
        body.extend(0u32.to_le_bytes());
        self.registered = Some(body);
        Ok(())
    }
    /// 网络工作线程取得原 SET_IP 正文，仍通过既有频道命令加密发送。
    pub fn registration(&mut self) -> Option<Vec<u8>> {
        self.registered.take()
    }
    /// 开发回放只设置本进程的入站延迟，不改线路格式和 NUDP 的重传时间。
    #[cfg(debug_assertions)]
    pub fn set_pvp_delay(&mut self, ms: u32) {
        self.pvp_delay_ms = ms;
    }

    /// 在来源校验之后、NUDP 收包之前延迟整份数据报。缩短延迟时旧包先出队，空轮询同样交付。
    #[cfg(debug_assertions)]
    fn delay_incoming(&mut self, now_ms: u32, incoming: &mut Vec<(u8, Vec<u8>)>) {
        let ms = if self.pvp_started { self.pvp_delay_ms } else { 0 };
        if ms == 0 && self.connections.values().all(|c| c.delayed.is_empty()) {
            return;
        }
        for (slot, blocks) in incoming.drain(..) {
            if let Some(peer) = self.connections.get_mut(&slot) {
                peer.delayed.push_back((now_ms, blocks));
            }
        }
        for (&slot, peer) in &mut self.connections {
            while let Some((at, _)) = peer.delayed.front() {
                if peer.ready && now_ms.wrapping_sub(*at) < ms {
                    break;
                }
                if let Some((_, blocks)) = peer.delayed.pop_front() {
                    incoming.push((slot, blocks));
                }
            }
        }
    }

    /// 实际套接字轮询与可靠重发；所有游戏消息在主线程活动对象中消费。
    pub fn poll(&mut self, now_ms: u32) -> Result<Vec<(u16, PeerMessage)>> {
        Ok(self.poll_inbox(now_ms)?.ordered().collect())
    }

    /// 后台线程只从设备中取出本批数据，交付顺序由本轮场景收件决定。
    pub fn poll_inbox(&mut self, now_ms: u32) -> Result<PeerInbox> {
        self.now_ms = now_ms;
        if self.relay_connecting.is_some()
            || self
                .connections
                .values()
                .any(|peer| peer.route == Some(Route::Relay) || !peer.ready)
        {
            self.connect_relay();
        }
        let mut incoming = Vec::new();
        let mut bytes = [0; 8192];
        for _ in 0..256 {
            let (length, address) = match self.udp.recv_from(&mut bytes) {
                Ok(value) => value,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == std::io::ErrorKind::ConnectionReset => continue,
                Err(error) => return Err(error.into()),
            };
            if length == 7
                && bytes[0] == 2
                && self.config.nat.contains(&address)
                && self.nat_stage < 3
            {
                // 原请求 1 从同端口返回，5 从另一端口返回；旧阶段的迟到回复不能推进新阶段。
                if self.nat_sent_ms.is_none()
                    || address != self.config.nat[usize::from(self.nat_stage != 0)]
                {
                    continue;
                }
                let ip = Ipv4Addr::from(u32::from_le_bytes(bytes[1..5].try_into()?));
                let port = u16::from_le_bytes(bytes[5..7].try_into()?);
                let observed = SocketAddrV4::new(ip, port);
                match self.nat_stage {
                    0 => {
                        self.outer = Some(observed);
                        if ip == self.inner_ip {
                            self.finish_nat(1, now_ms)?;
                        } else {
                            self.nat_stage = 1;
                            self.nat_sent_ms = None;
                            self.nat_tries = 0;
                        }
                    }
                    1 => {
                        if self.outer != Some(observed) {
                            self.finish_nat(3, now_ms)?;
                        } else {
                            self.nat_stage = 2;
                            self.nat_sent_ms = None;
                            self.nat_tries = 0;
                        }
                    }
                    2 => self.finish_nat(2, now_ms)?,
                    _ => {}
                }
                continue;
            }
            let slot = Block::decode_all(&bytes[..length]).ok().and_then(|blocks| {
                blocks.first().map(|block| match block {
                    Block::Ack { sender, .. } | Block::Data { sender, .. } => *sender,
                })
            });
            if let Some(slot) = slot
                && self.connections.get(&slot).is_some_and(|peer| {
                    address == SocketAddr::from((peer.address.inner_ip, peer.address.port))
                        || address == SocketAddr::from((peer.address.outer_ip, peer.address.port))
                })
            {
                incoming.push((slot, bytes[..length].to_vec()));
            } else {
                self.rejected_packets += 1;
            }
        }
        // 先处理已到达的答复，再判断交叉端口是否超时。
        self.nat_tick(now_ms)?;
        if let Some(relay) = &mut self.relay {
            match relay.poll() {
                Ok(packets) => {
                    for packet in packets {
                        if packet.kind == 3
                            && packet.target == self.config.account
                            && let Some((&slot, _)) = self
                                .connections
                                .iter()
                                .find(|(_, peer)| peer.address.account == packet.source)
                        {
                            incoming.push((slot, packet.blocks));
                        } else {
                            self.rejected_packets += 1;
                        }
                    }
                }
                Err(_) => {
                    self.relay = None;
                }
            }
        }
        #[cfg(debug_assertions)]
        self.delay_incoming(now_ms, &mut incoming);
        for (slot, blocks) in incoming {
            match self
                .core
                .as_mut()
                .context("peer membership missing")?
                .receive(slot, &blocks)
            {
                Ok(ack) if !ack.is_empty() => self.transmit(slot, &ack, None)?,
                Ok(_) => {}
                Err(_) => self.rejected_packets += 1,
            }
        }
        let delivered: Vec<_> = self
            .core
            .as_mut()
            .map(|core| core.drain_phases().collect())
            .unwrap_or_default();
        let mut result = Vec::new();
        for (aggregate, slot, bytes) in delivered {
            let Ok(message) = PeerMessage::decode(&bytes) else {
                self.rejected_packets += 1;
                continue;
            };
            if message.opcode == 0 {
                if message.body.len() != 3 || message.body[0] != slot {
                    self.rejected_packets += 1;
                    continue;
                }
                let route = match message.body[2] {
                    0 => Route::Inner,
                    1 => Route::Outer,
                    2 => Route::Relay,
                    _ => {
                        self.rejected_packets += 1;
                        continue;
                    }
                };
                match message.body[1] {
                    0 => self.check(slot, 1, route, now_ms)?,
                    1 => {
                        let peer = self.connections.get_mut(&slot).expect("registered peer");
                        if peer.route.is_none_or(|old| route < old) {
                            peer.route = Some(route);
                            peer.ready = true;
                            self.check(slot, 2, route, now_ms)?;
                        }
                    }
                    2 => {
                        let peer = self.connections.get_mut(&slot).expect("registered peer");
                        if peer.route.is_none_or(|old| route < old) {
                            peer.route = Some(route);
                            peer.ready = true;
                        }
                    }
                    _ => self.rejected_packets += 1,
                }
            } else if self.connections.get(&slot).is_some_and(|peer| peer.ready) {
                result.push((aggregate, slot, self.connections[&slot].address.actor_id, message));
            }
        }
        let checking: Vec<_> = self
            .connections
            .iter()
            .filter(|(_, peer)| !peer.ready && now_ms.wrapping_sub(peer.checked_ms) >= 600)
            .map(|(slot, _)| *slot)
            .collect();
        for slot in checking {
            for route in [Route::Inner, Route::Outer, Route::Relay] {
                self.check(slot, 0, route, now_ms)?;
            }
            self.connections
                .get_mut(&slot)
                .expect("registered peer")
                .checked_ms = now_ms;
        }
        let packets = self
            .core
            .as_mut()
            .map(|core| core.update(now_ms))
            .transpose()?
            .unwrap_or_default();
        for (slot, bytes) in packets {
            self.transmit(slot, &bytes, None)?;
        }
        Ok(PeerInbox(result))
    }
}

/// 开战前及结算后直通，战斗内支持时钟回绕、空轮询、同局改值及更换角色。
#[cfg(all(test, debug_assertions))]
#[test]
fn pvp_delay_lifecycle() -> Result<()> {
    let ip = Ipv4Addr::LOCALHOST;
    let endpoint = SocketAddr::from((ip, 0));
    let config = PeerConfig {
        access: None,
        account: 1,
        relay: endpoint,
        nat: [endpoint; 2],
        nat_hosts: Vec::new(),
    };
    let mut network = PeerNetwork::connect(config, ip)?;
    network.select(Some(1));
    network.pvp_room = Some(1);
    network.addresses.push(PeerAddress {
        actor_id: 2,
        inner_ip: ip,
        outer_ip: ip,
        port: 0,
        account: 2,
        nat: 0,
        mtu: crate::nudp::MAX_PACKET as u32,
        stamina: 0,
    });
    let mut seats = [None; 8];
    seats[..2].copy_from_slice(&[Some(1), Some(2)]);
    network.set_members(seats)?;
    network.connections.get_mut(&1).unwrap().ready = true;
    network.set_pvp_delay(180);
    let mut packets = vec![(1, vec![1])];
    network.delay_incoming(u32::MAX - 100, &mut packets);
    assert_eq!(packets, [(1, vec![1])]);

    network.notification(crate::pvp::START, &[])?;
    network.delay_incoming(u32::MAX - 99, &mut packets);
    assert!(packets.is_empty());
    network.delay_incoming(79, &mut packets);
    assert!(packets.is_empty());
    network.delay_incoming(80, &mut packets);
    assert_eq!(packets, [(1, vec![1])]);
    network.delay_incoming(81, &mut packets);
    assert!(packets.is_empty());
    network.set_pvp_delay(0);
    packets.push((1, vec![2]));
    network.delay_incoming(82, &mut packets);
    assert_eq!(packets, [(1, vec![1]), (1, vec![2])]);

    network.set_pvp_delay(180);
    network.delay_incoming(83, &mut packets);
    assert!(packets.is_empty());
    network.notification(crate::pvp::RESULT, &[])?;
    network.delay_incoming(84, &mut packets);
    assert_eq!(packets, [(1, vec![1]), (1, vec![2])]);
    network.notification(crate::pvp::START, &[])?;
    network.delay_incoming(85, &mut packets);
    assert!(packets.is_empty());
    network.select(None);
    network.delay_incoming(265, &mut packets);
    assert!(packets.is_empty());
    Ok(())
}

/// 原场景一次收件可覆盖多次设备读取，不能将第一批聚合段提前到下一批单包之前。
#[cfg(test)]
#[test]
fn multiple_poll_dispatch() {
    let row = |group, slot, actor, opcode| (group, slot, actor, PeerMessage {
        kind: 2, opcode, body: Vec::new(),
    });
    let mut inbox = PeerInbox(vec![row(false, 2, 9, 4), row(true, 2, 9, 0x15)]);
    inbox.append(PeerInbox(vec![row(false, 1, 27, 7), row(true, 1, 27, 5),
        row(true, 2, 9, 0x13), row(true, 2, 9, 0x14)]));
    let actual = inbox.ordered().map(|(sender, m)| (sender, m.opcode)).collect::<Vec<_>>();
    assert_eq!(actual, [(27, 7), (9, 4), (27, 5), (9, 0x15), (9, 0x13), (9, 0x14)]);
}
