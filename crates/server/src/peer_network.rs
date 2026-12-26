//! 参考 PeerRelayServer/NatProbeServer 的原生传输服务；账号授权跟随频道连接寿命。
use anyhow::{Context, Result};
use dnf_protocol::peer_network::{RELAY_CAPACITY, RelayPacket};
use dnf_protocol::tls::Ticket;
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use std::{
    collections::{BTreeMap, VecDeque},
    io::{Read, Write},
    net::{IpAddr, TcpListener, TcpStream, UdpSocket},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

type Grants = Arc<Mutex<BTreeMap<Ticket, u32>>>;
pub struct PeerServices {
    relay: u16,
    nat: [u16; 2],
    grants: Grants,
    stopped: Arc<AtomicBool>,
}
pub struct Lease {
    ticket: Ticket,
    grants: Grants,
}
impl Drop for Lease {
    /// 频道断开即撤销本连接的授权；同账号其它已认证频道租约继续有效。
    fn drop(&mut self) {
        if let Ok(mut grants) = self.grants.lock() {
            grants.remove(&self.ticket);
        }
    }
}
impl Drop for PeerServices {
    /// 最后一个频道服务所有者释放监听循环，不留下独立常驻服务。
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
    }
}
impl PeerServices {
    /// 只绑定本机网卡。指定映射时对外公布映射后的端口，未配置时沿用系统分配。
    pub fn start(
        host: IpAddr,
        ports: Option<&crate::network::Channel>,
        tls: Arc<ServerConfig>,
    ) -> Result<Self> {
        let (relay, nat) = ports.map_or((0, [0, 0]), |row| (row.relay, row.nat));
        let listener = TcpListener::bind((host, relay))
            .with_context(|| format!("无法监听中继 TCP {host}:{relay}"))?;
        listener.set_nonblocking(true)?;
        let bind = |port| UdpSocket::bind((host, port))
            .with_context(|| format!("无法监听探测 UDP {host}:{port}"));
        let sockets = [bind(nat[0])?, bind(nat[1])?];
        for socket in &sockets {
            socket.set_nonblocking(true)?;
        }
        let (relay, nat) = match ports {
            Some(row) => row.published(),
            None => (listener.local_addr()?.port(),
                [sockets[0].local_addr()?.port(), sockets[1].local_addr()?.port()]),
        };
        let result = Self {
            relay,
            nat,
            grants: Arc::default(),
            stopped: Arc::default(),
        };
        let grants = result.grants.clone();
        let stopped = result.stopped.clone();
        std::thread::spawn(move || relay_loop(listener, grants, stopped, tls));
        let stopped = result.stopped.clone();
        std::thread::spawn(move || nat_loop(sockets, stopped));
        Ok(result)
    }
    /// 只有已认证的非零账号可登记中继，不能通过裸中继注册生成频道授权。
    pub fn admit(&self, account: u32, ticket: Ticket) -> Result<Lease> {
        anyhow::ensure!(account != 0, "zero peer account");
        let mut grants = self
            .grants
            .lock()
            .map_err(|_| anyhow::anyhow!("peer grants poisoned"))?;
        anyhow::ensure!(!grants.contains_key(&ticket), "duplicate channel ticket");
        grants.insert(ticket, account);
        Ok(Lease {
            ticket,
            grants: self.grants.clone(),
        })
    }
    /// 原频道初始化布局，保留全部保留字段和两个 NAT 端口。
    pub fn channel_info(&self, host: IpAddr, number: u8, name: &[u8]) -> Vec<u8> {
        let mut body = vec![0; 16];
        dnf_protocol::put_string(&mut body, name);
        body.extend(1u32.to_le_bytes());
        body.extend(1u32.to_le_bytes());
        body.extend([crate::SERVER_GROUP, number]);
        body.extend(
            (std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs() as u32)
                .to_le_bytes(),
        );
        body.extend(1u32.to_le_bytes());
        dnf_protocol::put_string(&mut body, host.to_string().as_bytes());
        for port in self.nat {
            body.extend(u32::from(port).to_le_bytes());
        }
        body
    }
    /// 原 BuildLoginOk 的账号、中继主机、TCP/UDP 端口和尾部八个保留字节。
    pub fn login_ok(&self, host: IpAddr, account: u32, kind: u8) -> Vec<u8> {
        let mut body = vec![1, 0, 4, kind, 1, 0];
        body.extend(account.to_le_bytes());
        dnf_protocol::put_string(&mut body, host.to_string().as_bytes());
        body.extend(u32::from(self.relay).to_le_bytes());
        body.extend(0u32.to_le_bytes());
        body.extend([0; 8]);
        body
    }
}
struct Connection {
    stream: crate::tls::Relay,
    ticket: Option<Ticket>,
    account: Option<u32>,
    input: Vec<u8>,
    output: VecDeque<u8>,
    last: Instant,
    dead: bool,
}
impl Connection {
    /// 每个套接字拥有独立半帧与短写缓冲，不跨账号共享 TCP 分帧状态。
    fn new(stream: TcpStream, config: Arc<ServerConfig>) -> Result<Self> {
        stream.set_nonblocking(true)?;
        stream.set_nodelay(true)?;
        Ok(Self {
            stream: StreamOwned::new(ServerConnection::new(config)?, stream),
            ticket: None,
            account: None,
            input: Vec::new(),
            output: VecDeque::new(),
            last: Instant::now(),
            dead: false,
        })
    }
    /// 有界读取后交给同一中继头解析器，不允许恶意长度积累无界内存。
    fn read(&mut self) -> Result<Vec<RelayPacket>> {
        let mut bytes = [0; 16384];
        let mut packets = Vec::new();
        for _ in 0..16 {
            match self.stream.read(&mut bytes) {
                // 同一轮可能先读到最后一批完整帧再读到 FIN，先转发完整帧，下一轮才收尾。
                Ok(0) if !packets.is_empty() => break,
                Ok(0) => anyhow::bail!("relay EOF"),
                Ok(count) => self.input.extend_from_slice(&bytes[..count]),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(error)
                    if error.kind() == std::io::ErrorKind::UnexpectedEof && !packets.is_empty() =>
                {
                    break;
                }
                Err(error) => return Err(error.into()),
            }
            if self.ticket.is_none() {
                anyhow::ensure!(
                    self.stream.conn.alpn_protocol() == Some(dnf_protocol::tls::RELAY),
                    "relay TLS protocol required"
                );
                let size = std::mem::size_of::<Ticket>();
                if self.input.len() < size {
                    continue;
                }
                self.ticket = Some(self.input[..size].try_into()?);
                self.input.drain(..size);
            }
            while let Some(packet) = RelayPacket::take(&mut self.input)? {
                packets.push(packet);
            }
            anyhow::ensure!(self.input.len() <= RELAY_CAPACITY, "relay input overflow");
        }
        Ok(packets)
    }
    /// 原 51199 字节输出容量用尽时由入队端丢包，此处正确保留短写余部。
    fn write(&mut self) -> Result<()> {
        while !self.output.is_empty() {
            let (bytes, _) = self.output.as_slices();
            match self.stream.write(bytes) {
                Ok(0) => anyhow::bail!("relay write EOF"),
                Ok(count) => {
                    self.output.drain(..count);
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }
}
/// 注册前五秒、注册后三十秒无数据即释放；中继只转发正文，不结算 HP/MP。
fn relay_loop(
    listener: TcpListener,
    grants: Grants,
    stopped: Arc<AtomicBool>,
    tls: Arc<ServerConfig>,
) {
    let mut connections: BTreeMap<u64, Connection> = BTreeMap::new();
    let mut registered = BTreeMap::new();
    let mut next = 0u64;
    while !stopped.load(Ordering::Acquire) {
        for _ in 0..100 {
            let Ok((stream, _)) = listener.accept() else {
                break;
            };
            if connections.len() < 100
                && let Ok(connection) = Connection::new(stream, tls.clone())
            {
                connections.insert(next, connection);
                next = next.wrapping_add(1);
            }
        }
        let mut received = Vec::new();
        for (&id, connection) in &mut connections {
            let authorized = connection.account.is_none_or(|account| {
                connection.ticket.is_some_and(|ticket| {
                    grants
                        .lock()
                        .is_ok_and(|grants| grants.get(&ticket) == Some(&account))
                })
            });
            if !authorized
                || connection.last.elapsed()
                    > Duration::from_secs(if connection.account.is_some() { 30 } else { 5 })
            {
                connection.dead = true;
                continue;
            }
            match connection.read() {
                Ok(packets) => received.extend(packets.into_iter().map(|packet| (id, packet))),
                Err(_) => connection.dead = true,
            }
        }
        for (id, mut packet) in received {
            let Some(connection) = connections
                .get_mut(&id)
                .filter(|connection| !connection.dead)
            else {
                continue;
            };
            match packet.kind {
                0 => {
                    if connection.account.is_none()
                        && packet.blocks.is_empty()
                        && packet.source == packet.target
                        && packet.source != 0
                        && let Some(ticket) = connection.ticket
                        && grants
                            .lock()
                            .is_ok_and(|grants| grants.get(&ticket) == Some(&packet.source))
                    {
                        connection.account = Some(packet.source);
                        connection.last = Instant::now();
                        if let Some(old) = registered.insert(packet.source, id)
                            && old != id
                            && let Some(connection) = connections.get_mut(&old)
                        {
                            connection.dead = true;
                        }
                    } else {
                        connection.dead = true;
                    }
                }
                1 if connection.account == Some(packet.source) => {
                    connection.last = Instant::now();
                    packet.kind = 3;
                    if let Some(destination) = registered
                        .get(&packet.target)
                        .and_then(|id| connections.get_mut(id))
                        .filter(|connection| !connection.dead)
                        && let Ok(bytes) = packet.encode()
                        && destination.output.len() + bytes.len() <= RELAY_CAPACITY
                    {
                        destination.output.extend(bytes);
                    }
                }
                _ => connection.dead = true,
            }
        }
        for connection in connections.values_mut() {
            if !connection.dead && connection.write().is_err() {
                connection.dead = true;
            }
        }
        connections.retain(|id, connection| {
            if connection.dead {
                if let Some(account) = connection.account
                    && registered.get(&account) == Some(id)
                {
                    registered.remove(&account);
                }
                let _ = connection.stream.sock.shutdown(std::net::Shutdown::Both);
                false
            } else {
                true
            }
        });
        std::thread::sleep(Duration::from_millis(5));
    }
}
/// NAT 请求 1 原端口应答、请求 5 交叉端口应答，IP 及端口使用原七字节布局。
fn nat_loop(sockets: [UdpSocket; 2], stopped: Arc<AtomicBool>) {
    let mut counts: BTreeMap<IpAddr, usize> = BTreeMap::new();
    let mut window = Instant::now();
    let mut total = 0;
    while !stopped.load(Ordering::Acquire) {
        if window.elapsed() >= Duration::from_secs(1) {
            counts.clear();
            total = 0;
            window = Instant::now();
        }
        for (index, socket) in sockets.iter().enumerate() {
            let mut bytes = [0; 64];
            while let Ok((length, address)) = socket.recv_from(&mut bytes) {
                let IpAddr::V4(ip) = address.ip() else {
                    continue;
                };
                if length != 1 || !matches!(bytes[0], 1 | 5) || total >= 256 {
                    continue;
                }
                let count = counts.entry(address.ip()).or_default();
                if *count >= 32 {
                    continue;
                }
                *count += 1;
                total += 1;
                let mut response = vec![2];
                response.extend(u32::from(ip).to_le_bytes());
                response.extend(address.port().to_le_bytes());
                let sender = if bytes[0] == 5 { 1 - index } else { index };
                let _ = sockets[sender].send_to(&response, address);
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}
