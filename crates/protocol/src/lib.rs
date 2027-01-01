//! Citris 2009 角色会话协议；客户端与服务端共用有界字节读取及线帧编解码。
use aes::{
    Aes128,
    cipher::{BlockDecrypt, BlockEncrypt, KeyInit, generic_array::GenericArray},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
pub mod account;
pub mod avatar;
pub mod channel;
mod channel_rtt;
pub mod chat;
pub mod creature;
pub mod dungeon;
pub mod enchant;
pub mod inventory;
pub mod commerce;
pub mod mail;
pub mod auction;
pub mod exchange;
pub mod private_store;
pub mod npc;
pub mod production;
pub mod upgrade;
pub mod cash_shop;
pub mod item_attr;
pub mod booster;
pub mod nudp;
pub mod options;
pub mod party;
pub mod peer;
mod peer_mtu;
pub mod peer_network;
pub mod player;
pub mod pvp;
pub mod warroom;
pub mod guild;
pub mod blacklist;
pub mod friends;
pub mod mentor;
pub mod disjoint;
pub mod quest;
pub mod skill;
pub mod tls;
pub mod town;
use std::{
    io::{Read, Write},
    time::Duration,
};

pub const MAX_FRAME: usize = 4 * 1024 * 1024;
pub const LOGIN: u16 = 1;
pub const USERINFO: u16 = 2;
pub const GET_USERINFO: u16 = 8;
pub const SELECT: u16 = 4;
pub const CREATE: u16 = 5;
pub const DELETE: u16 = 6;
pub const RETURN: u16 = 7;
/// 项目扩展为每账号二十个角色。名册仍使用原来的 u16 数量和槽号。
pub const MAX_CHARACTERS: usize = 20;
/// 名册和 USERINFO0 只接收六个可选职业，不接受技能表的公共职业号。
pub const PLAYABLE_JOB_COUNT: u8 = 6;
/// 重写项目使用独立端口，避免占用本机 Citris 启动器的 17002。
#[cfg(not(feature = "packaged"))]
pub const DEFAULT_SERVER: &str = "127.0.0.1:18002";
#[cfg(feature = "packaged")]
pub const DEFAULT_SERVER: &str = "localhost:18002";
/// 安装到应用程序目录后，两端使用同一用户的可写数据目录，避免写入签名包。
#[cfg(all(target_os = "macos", feature = "packaged"))]
pub fn macos_data_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(|home| std::path::PathBuf::from(home).join("Library/Application Support/dnf-classic"))
}

/// 频道目录和中继使用 IPv4，localhost 在双栈系统也固定走本机 IPv4 回环，TLS 仍校验原主机名。
pub fn channel_endpoint(address: &str) -> std::borrow::Cow<'_, str> {
    if let Some((host, port)) = address.rsplit_once(':')
        && host.eq_ignore_ascii_case("localhost")
    {
        return format!("{}:{port}", std::net::Ipv4Addr::LOCALHOST).into();
    }
    address.into()
}

#[derive(Debug)]
pub struct Rejected {
    pub opcode: u16,
    pub code: u8,
}
impl std::fmt::Display for Rejected {
    /// 为日志保留原始命令和错误码，不丢失协议诊断。
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            output,
            "server rejected command {}: error {}",
            self.opcode, self.code
        )
    }
}
impl std::error::Error for Rejected {}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Appearance {
    pub slot: u8,
    pub item: u32,
    pub attribute: u8,
    pub look: u32,
    pub enchant: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Character {
    pub slot: u16,
    pub name: String,
    pub job: u8,
    pub growth: u8,
    pub level: u8,
    pub pvp_grade: u8,
    pub appearance: Vec<Appearance>,
}

impl Character {
    /// USERINFO0 和角色列表共用 424884 的组合字节，只有低四位是 CHR 成长索引。
    pub fn grow_type(&self) -> u8 {
        self.growth & 0x0f
    }

    /// 原 42488D..4248A4 只保留高半字节中的三位，觉醒不参与成长乘加。
    pub fn awakening_type(&self) -> u8 {
        (self.growth >> 4) & 7
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Frame {
    pub kind: u8,
    pub opcode: u16,
    pub body: Vec<u8>,
}

pub struct Reader<'a> {
    body: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    /// 创建不复制正文的有界字段读取器。
    pub fn new(body: &'a [u8]) -> Self {
        Self { body, at: 0 }
    }
    /// 读取指定长度，溢出或截断时保持失败。
    pub fn take(&mut self, length: usize) -> Result<&'a [u8]> {
        let end = self
            .at
            .checked_add(length)
            .context("packet length overflow")?;
        ensure!(end <= self.body.len(), "truncated packet field");
        let result = &self.body[self.at..end];
        self.at = end;
        Ok(result)
    }
    /// 读取无符号单字节字段。
    pub fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    /// 读取小端双字节字段。
    pub fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into()?))
    }
    /// 读取小端四字节字段。
    pub fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }
    /// 读取带四字节长度的字符串，分配前核对长度上限。
    pub fn string(&mut self, maximum: usize) -> Result<String> {
        let length = self.u32()? as usize;
        ensure!(length <= maximum, "wire string exceeds limit");
        decode_text(self.take(length)?)
    }
    /// 邮件正文与店名按 GBK 计长，保留原来的换行等字符，禁止内嵌终止符。
    pub fn gbk_text(&mut self, maximum: usize) -> Result<String> {
        let length = self.u32()? as usize;
        ensure!(length <= maximum, "wire string exceeds limit");
        decode_gbk(self.take(length)?)
    }
    /// 角色名等字段不允许控制字符。部分 GBK 串也是合法 UTF-8，不能据此改换字符集。
    pub fn gbk_string(&mut self, maximum: usize) -> Result<String> {
        let text = self.gbk_text(maximum)?;
        ensure!(!text.chars().any(char::is_control), "invalid client text");
        Ok(text)
    }
    /// 验证包体恰好消耗完毕。
    pub fn finish(&self) -> Result<()> {
        ensure!(self.at == self.body.len(), "packet trailing bytes");
        Ok(())
    }
    /// 验证命令剩余部分仅为 AES 块对齐的零填充。
    pub fn padding(&self) -> Result<()> {
        ensure!(
            self.body.len() == self.at || self.body.len() == self.at.div_ceil(16) * 16,
            "invalid command padding length"
        );
        ensure!(
            self.body[self.at..].iter().all(|b| *b == 0),
            "nonzero command padding"
        );
        Ok(())
    }
}

/// 读取中文客户端的 UTF-8 或 GBK 正文，不插入替代字符或接受内嵌终止符。
pub fn decode_text(raw: &[u8]) -> Result<String> {
    ensure!(!raw.contains(&0), "NUL in wire string");
    if let Ok(text) = std::str::from_utf8(raw) {
        return Ok(text.into());
    }
    decode_gbk(raw)
}

/// 按中文代码页解析已单独核对长度的原始字段，不根据字节的 UTF-8 合法性猜测编码。
pub fn decode_gbk(raw: &[u8]) -> Result<String> {
    ensure!(!raw.contains(&0), "NUL in wire string");
    Ok(encoding_rs::GBK
        .decode_without_bom_handling_and_without_replacement(raw)
        .context("invalid client text")?
        .into_owned())
}

/// 按本机中文客户端代码页编码角色名，返回实际协议字节数。
pub fn name_bytes(text: &str) -> Result<Vec<u8>> {
    ensure!(
        !text.is_empty() && !text.chars().any(char::is_control),
        "invalid character name"
    );
    let (raw, _, failed) = encoding_rs::GBK.encode(text);
    ensure!(
        !failed && raw.len() <= 29,
        "character name exceeds 29 GBK bytes or is not representable"
    );
    Ok(raw.into_owned())
}

/// 写入带四字节长度的原始字符串。
pub fn put_string(output: &mut Vec<u8>, raw: &[u8]) {
    output.extend_from_slice(&(raw.len() as u32).to_le_bytes());
    output.extend_from_slice(raw);
}

/// 复现固定客户端第零个 AES-ECB 会话密钥的静态表派生结果。
fn cipher() -> Aes128 {
    Aes128::new(GenericArray::from_slice(&[
        55, 58, 59, 58, 55, 56, 54, 55, 53, 59, 53, 49, 59, 51, 56, 53,
    ]))
}

/// 接收固定长度头和有界正文，避免 TCP 分片改变消息边界。
fn read_raw(reader: &mut impl Read, client: bool, limit: usize) -> Result<(Frame, u16)> {
    let mut header = vec![0; if client { 13 } else { 7 }];
    reader.read_exact(&mut header)?;
    ensure!(header[0] <= 1, "invalid frame kind");
    let size = u32::from_le_bytes(header[3..7].try_into()?) as usize;
    ensure!(
        (header.len()..=limit).contains(&size),
        "frame size outside bounds"
    );
    let mut body = vec![0; size - header.len()];
    reader.read_exact(&mut body)?;
    let sequence = if client {
        u16::from_le_bytes(header[11..13].try_into()?)
    } else {
        0
    };
    if client {
        ensure!(
            header[0] == 1 && header[7..11] == [0; 4] && body.len().is_multiple_of(16),
            "invalid client command"
        );
        for block in body.as_chunks_mut::<16>().0 {
            cipher().decrypt_block(GenericArray::from_mut_slice(block));
        }
    } else {
        for byte in &mut body {
            *byte = byte.rotate_left(6) ^ 0xb5;
        }
        if header[0] == 0 {
            ensure!(
                body.len() >= 4 && body[body.len() - 4..] == [0; 4],
                "notification slack missing"
            );
            body.truncate(body.len() - 4);
        }
    }
    Ok((
        Frame {
            kind: header[0],
            opcode: u16::from_le_bytes(header[1..3].try_into()?),
            body,
        },
        sequence,
    ))
}

/// 接收 AES 加密的十三字节头客户端命令。
pub fn read_command(reader: &mut impl Read) -> Result<(Frame, u16)> {
    read_raw(reader, true, MAX_FRAME)
}
/// 已选角后只读取 06 与定长 2E。七字节头存放 CRC，严禁按频道长度分配。
pub fn read_play_command(reader: &mut impl Read) -> Result<(Frame, u16)> {
    let mut kind = [0];
    reader.read_exact(&mut kind)?;
    let mut input = kind.as_slice().chain(reader);
    if kind[0] != 2 {
        return read_command(&mut input);
    }
    let mut header = [0; 7];
    input.read_exact(&mut header)?;
    let size = match u16::from_le_bytes([header[1], header[2]]) {
        peer::SET_MASTER => 6,
        peer::CREATE_APC => peer::EQUIPMENT_APC_BODY,
        peer::DESTROY_OBJECT => 4,
        _ => bail!("unexpected channel peer message"),
    };
    let mut raw = [0; 7 + peer::EQUIPMENT_APC_BODY];
    raw[..7].copy_from_slice(&header);
    input.read_exact(&mut raw[7..7 + size])?;
    let p = nudp::PeerMessage::decode(&raw[..7 + size])?;
    let frame = Frame { kind: p.kind, opcode: p.opcode, body: p.body };
    // 只有 AES 命令带有序号，调用方在处理对等包后直接继续读。
    Ok((frame, 0))
}

/// 服务端只对 50FF2E 的 06 回送控制权确认。
fn read_master(reader: &mut impl Read) -> Result<Frame> {
    let mut raw = [0; 7 + 6];
    reader.read_exact(&mut raw)?;
    let p = nudp::PeerMessage::decode(&raw)?;
    ensure!(
        (p.kind, p.opcode) == (2, peer::SET_MASTER),
        "unexpected channel peer message"
    );
    Ok(Frame {
        kind: p.kind,
        opcode: p.opcode,
        body: p.body,
    })
}

/// 未认证频道只允许握手和凭据长度范围，先检查头再分配正文。
pub fn read_account_command(reader: &mut impl Read) -> Result<(Frame, u16)> {
    let size = 2 + 4 + account::ACCOUNT_BYTES + 4 + account::PASSWORD_BYTES;
    read_raw(reader, true, 13 + size.div_ceil(16) * 16)
}
/// 接收七字节头和旋转异或正文的服务端帧。
pub fn read_server(reader: &mut impl Read) -> Result<Frame> {
    Ok(read_raw(reader, false, MAX_FRAME)?.0)
}

/// 写出客户端命令，正文使用零填充 AES-128-ECB。
pub fn write_command(
    writer: &mut impl Write,
    opcode: u16,
    sequence: u16,
    body: &[u8],
) -> Result<()> {
    ensure!(body.len() <= MAX_FRAME - 29, "command too large");
    let mut encrypted = body.to_vec();
    encrypted.resize(body.len().div_ceil(16) * 16, 0);
    for block in encrypted.as_chunks_mut::<16>().0 {
        cipher().encrypt_block(GenericArray::from_mut_slice(block));
    }
    let mut raw = vec![1];
    raw.extend_from_slice(&opcode.to_le_bytes());
    raw.extend_from_slice(&((13 + encrypted.len()) as u32).to_le_bytes());
    raw.extend_from_slice(&[0; 4]);
    raw.extend_from_slice(&sequence.to_le_bytes());
    raw.extend_from_slice(&encrypted);
    writer.write_all(&raw)?;
    Ok(())
}

/// 写出服务端帧，通知固定保留四字节零尾部。
pub fn write_server(writer: &mut impl Write, frame: &Frame) -> Result<()> {
    ensure!(
        frame.kind <= 1 && frame.body.len() < MAX_FRAME - 11,
        "invalid server frame"
    );
    let mut body = frame.body.clone();
    if frame.kind == 0 {
        body.extend_from_slice(&[0; 4]);
    }
    for byte in &mut body {
        *byte = (*byte ^ 0xb5).rotate_right(6);
    }
    let mut raw = vec![frame.kind];
    raw.extend_from_slice(&frame.opcode.to_le_bytes());
    raw.extend_from_slice(&((7 + body.len()) as u32).to_le_bytes());
    raw.extend_from_slice(&body);
    writer.write_all(&raw)?;
    Ok(())
}

/// 两种 USERINFO 身份通知使用相同的十四字节外观行。
fn put_appearance(out: &mut Vec<u8>, rows: &[Appearance]) -> Result<()> {
    ensure!(rows.len() <= 23, "too many appearance rows");
    out.push(rows.len() as u8);
    for a in rows {
        out.push(a.slot);
        out.extend_from_slice(&a.item.to_le_bytes());
        out.push(a.attribute);
        out.extend_from_slice(&a.look.to_le_bytes());
        out.extend_from_slice(&a.enchant.to_le_bytes());
    }
    Ok(())
}

/// 完整读取外观数组，避免将后续公会、宠物字段误读为另一名角色。
fn read_appearance(r: &mut Reader<'_>) -> Result<Vec<Appearance>> {
    let count = r.u8()?;
    ensure!(count <= 23, "invalid appearance count");
    (0..count)
        .map(|_| {
            Ok(Appearance {
                slot: r.u8()?,
                item: r.u32()?,
                attribute: r.u8()?,
                look: r.u32()?,
                enchant: r.u32()?,
            })
        })
        .collect()
}

/// 编码 Citris2009 前端 USERINFO 子类型 2 的角色列表。
pub fn roster_body(characters: &[Character]) -> Result<Vec<u8>> {
    ensure!(
        characters.len() <= MAX_CHARACTERS,
        "roster exceeds capacity"
    );
    let mut out = vec![2];
    out.extend_from_slice(&(characters.len() as u16).to_le_bytes());
    let mut occupied = [false; MAX_CHARACTERS];
    for c in characters {
        let slot = usize::from(c.slot);
        ensure!(slot < MAX_CHARACTERS && !occupied[slot], "invalid roster slot");
        occupied[slot] = true;
        out.extend_from_slice(&c.slot.to_le_bytes());
        put_string(&mut out, &name_bytes(&c.name)?);
        out.extend_from_slice(&[c.job, c.growth, c.level, c.pvp_grade, 0]);
        put_appearance(&mut out, &c.appearance)?;
        out.extend_from_slice(&[0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    }
    Ok(out)
}

/// 解析角色列表的实际字段及外观记录，拒绝重复槽位或越界职业。
pub fn parse_roster(body: &[u8]) -> Result<Vec<Character>> {
    let mut r = Reader::new(body);
    ensure!(r.u8()? == 2, "not a character roster");
    let count = r.u16()? as usize;
    ensure!(count <= MAX_CHARACTERS, "roster exceeds capacity");
    let mut result: Vec<Character> = Vec::new();
    for _ in 0..count {
        let slot = r.u16()?;
        ensure!(
            usize::from(slot) < MAX_CHARACTERS && !result.iter().any(|c| c.slot == slot),
            "invalid roster slot"
        );
        let name = r.gbk_string(29)?;
        let job = r.u8()?;
        ensure!(job < PLAYABLE_JOB_COUNT, "invalid roster job");
        let growth = r.u8()?;
        let level = r.u8()?;
        let pvp_grade = r.u8()?;
        r.u8()?;
        let appearance = read_appearance(&mut r)?;
        r.take(12)?;
        result.push(Character {
            slot,
            name,
            job,
            growth,
            level,
            pvp_grade,
            appearance,
        });
    }
    r.finish()?;
    Ok(result)
}

/// 4DABF0 对部位 9 的职业查询。仅为空槽提供默认 EQU，不向背包发放实例。
pub fn default_weapon(job: u8) -> Result<u32> {
    [27900, 29000, 31300, 33300, 35000, 31300]
        .get(usize::from(job))
        .copied()
        .context("unknown character job")
}

/// 保留 CitrisCompat 的名册线槽顺序，武器与客户端空槽查询共用 4DABF0。
pub fn default_appearance(job: u8) -> Result<Vec<Appearance>> {
    let weapon = default_weapon(job)?;
    let items = [
        [39400, 40600, 41000, 41800, 42200, weapon],
        [43400, 44600, 45000, 45800, 46200, weapon],
        [47400, 48600, 49000, 49800, 50200, weapon],
        [51400, 52600, 53000, 53800, 54200, weapon],
        [55400, 56600, 57000, 57800, 58200, weapon],
        [1610000, 1640000, 1650000, 1670000, 1680000, weapon],
    ];
    let row = items
        .get(usize::from(job))
        .context("unknown character job")?;
    Ok([1, 4, 5, 7, 8, 9]
        .into_iter()
        .zip(row)
        .map(|(slot, &item)| Appearance {
            slot,
            item,
            attribute: 0,
            look: 0,
            enchant: 0,
        })
        .collect())
}

const RESPONSE_TIMEOUT: Duration = Duration::from_secs(5);

#[cfg(all(debug_assertions, not(feature = "packaged")))]
static REPLAY_WAIT: std::sync::OnceLock<Duration> = std::sync::OnceLock::new();

/// 仅开发版离屏回放在启动网络线程前设置。服务端及普通窗口不启用测试等待时间。
#[cfg(all(debug_assertions, not(feature = "packaged")))]
pub fn set_replay_wait(timeout: Duration) {
    let _ = REPLAY_WAIT.set(timeout);
}

/// 保留每次请求的绝对截止时间，离屏事件与网络响应共用测试脚本指定的等待下限。
#[cfg(all(debug_assertions, not(feature = "packaged")))]
pub fn replay_wait(timeout: Duration) -> Duration {
    REPLAY_WAIT.get().copied().unwrap_or_default().max(timeout)
}

/// 只有登录和注册命令应答需要等待服务端校验凭据，同号通知仍用普通时限。
fn response_timeout(kind: u8, opcode: u16) -> Duration {
    match (kind, opcode) {
        (1, LOGIN | account::REGISTER) => tls::PRE_AUTH_TIMEOUT,
        _ => RESPONSE_TIMEOUT,
    }
}

pub struct Client {
    pub channel: channel::ChannelInfo,
    stream: tls::ClientStream,
    sequence: u16,
    heartbeats: channel_rtt::Heartbeats,
    pub player_data: player::PlayerData,
    pub options: options::GameOptions,
    pub peer_config: Option<peer_network::PeerConfig>,
    input: Vec<u8>,
    notifications: std::collections::VecDeque<Frame>,
    masters: peer::Assignments,
}

impl Drop for Client {
    /// 退出或替换频道连接时先发送 TLS 关闭通知，连接已经中断时保留原始错误。
    fn drop(&mut self) {
        self.stream.conn.send_close_notify();
        let _ = self.stream.flush();
    }
}

impl Client {
    /// 真机部署检查只接收频道通知并完成 TLS、PVF 握手，不发送登录或注册请求。
    #[cfg(target_os = "ios")]
    pub fn check_channel(target: &tls::ChannelTarget, pvf: &tls::PvfCheck) -> Result<()> {
        Self::handshake(target, pvf).map(|_| ())
    }

    /// 注册和登录共享连接、频道通知与初始命令序号。
    fn handshake(target: &tls::ChannelTarget, pvf: &tls::PvfCheck) -> Result<(Self, Frame, tls::RelayAccess)> {
        let socket = target.resolve()?;
        #[cfg(target_os = "android")]
        let socket = target.route(socket);
        let (stream, access) = tls::channel(target, socket, pvf)?;
        #[cfg(target_os = "android")]
        eprintln!("DNF_CHANNEL {socket} TLS/PVF OK");
        let mut this = Self {
            channel: Default::default(),
            stream,
            sequence: 0,
            heartbeats: Default::default(),
            player_data: Default::default(),
            options: Default::default(),
            peer_config: None,
            input: Vec::new(),
            notifications: Default::default(),
            masters: Default::default(),
        };
        let channel = this.wait(0, 1)?;
        this.channel = channel::ChannelInfo::read(&mut Reader::new(&channel.body))?;
        this.wait(0, 0)?;
        this.send(0, &[])?;
        Ok((this, channel, access))
    }
    /// 只有通过 LOGIN 校验才消费频道授权并请求角色列表。
    pub fn connect(target: &tls::ChannelTarget, name: &str, password: &str, pvf: &tls::PvfCheck) -> Result<(Self, Vec<Character>)> {
        let body = account::encode(name, password, false)?;
        let (mut this, channel, access) = Self::handshake(target, pvf)?;
        this.send(LOGIN, &body)?;
        let login = this.ok(LOGIN)?;
        let mut peer = peer_network::PeerConfig::parse(&channel.body, &login)?;
        #[cfg(target_os = "android")]
        {
            peer.relay = target.route(peer.relay);
            peer.nat = peer.nat.map(|addr| target.route(addr));
            for host in &mut peer.nat_hosts {
                *host = host.map(|addr| target.route(addr));
            }
        }
        peer.access = Some(access);
        this.peer_config = Some(peer);
        // 与名册请求并行，按频道顺序收回首个样本，不多等一次网络往返。
        this.poll_heartbeat()?;
        let roster = this.roster()?;
        Ok((this, roster))
    }
    /// 单调递增命令序号，所有请求共用同一 TCP 会话。
    pub fn send(&mut self, opcode: u16, body: &[u8]) -> Result<()> {
        self.send_channel(opcode, body, false)
    }
    /// 计时从写入本次心跳前开始，所有命令仍使用同一套序号与帧格式。
    fn send_channel(&mut self, opcode: u16, body: &[u8], measurement: bool) -> Result<()> {
        let sent = (opcode == pvp::HEART_BEAT).then(std::time::Instant::now);
        write_command(&mut self.stream, opcode, self.sequence, body)?;
        self.sequence = self.sequence.wrapping_add(1);
        if let Some(sent) = sent {
            self.heartbeats.sent(sent, measurement);
        }
        Ok(())
    }
    /// UDP 与频道认证使用同一真实本地 IPv4，不从对端地址反推本机地址。
    pub fn local_ipv4(&self) -> Result<std::net::Ipv4Addr> {
        match self.stream.sock.local_addr()?.ip() {
            std::net::IpAddr::V4(address) => Ok(address),
            _ => bail!("peer session requires IPv4"),
        }
    }
    /// 原 SET_IP 仍走频道命令序号及成功回应，不能把中继注册等同于地址登记。
    pub fn register_peer_address(&mut self, body: &[u8]) -> Result<()> {
        self.send(peer_network::SET_IP, body)?;
        self.ok(peer_network::SET_IP)?;
        Ok(())
    }
    /// 房主将原包送交已认证频道登记，不占用普通命令的序号。
    pub fn prepare_peer(&mut self, p: nudp::PeerMessage) -> Result<Option<nudp::PeerMessage>> {
        // 42 的第二项可能是召唤 APC 的运行编号。先把原 2E 交给已认证连接，再广播给队友。
        if (p.kind, p.opcode) == (2, peer::CREATE_APC) && p.body.len() == peer::MAP_APC_BODY {
            // 预留 APC 已由通知 29 登记，只经对等通道传递，不能作为装备 APC 写入 TLS。
            peer::MapApcPacket::decode(&p.body)?;
        } else if (p.kind, p.opcode) == (2, peer::CREATE_APC) {
            let actor = peer::SummonActorPacket::decode(p.opcode, &p.body)?;
            if actor.options == peer::SummonOptions::equipment(actor.options.duration)
                || (actor.source[0] == peer::MAP_OBJECT_NETWORK
                    && actor.options == peer::SummonOptions::action(actor.options.duration, false))
            {
                self.stream.write_all(&p.encode())?;
            }
        }
        if p.destroyed_apc().is_some() {
            self.stream.write_all(&p.encode())?;
        }
        if (p.kind, p.opcode) != (2, peer::SET_MASTER) {
            return Ok(self.masters.outbound(p));
        }
        ensure!(p.body.len() == 6, "invalid control packet");
        self.stream.write_all(&p.encode())?;
        self.masters.submit(p);
        Ok(None)
    }

    /// 只在频道回送确认后广播，等待时不阻塞 UDP、保活和其他命令。
    pub fn take_confirmed_peers(&mut self) -> Vec<nudp::PeerMessage> {
        std::mem::take(&mut self.masters.ready)
    }

    /// 同步等待和空闲轮询共用持久缓冲，TCP 的半个包头或半个正文不能被超时丢弃。
    fn buffered_frame(&mut self) -> Result<Option<Frame>> {
        if self.input.len() < 7 {
            return Ok(None);
        }
        if self.input[0] == 2 {
            if self.input.len() < 7 + 6 {
                return Ok(None);
            }
            let frame = read_master(&mut self.input.as_slice())?;
            self.input.drain(..7 + 6);
            return Ok(Some(frame));
        }
        let size = u32::from_le_bytes(self.input[3..7].try_into()?) as usize;
        ensure!((7..=MAX_FRAME).contains(&size), "frame size outside bounds");
        if self.input.len() < size {
            return Ok(None);
        }
        let frame = read_server(&mut &self.input[..size])?;
        self.input.drain(..size);
        Ok(Some(frame))
    }
    /// 所有通知先更新协议资料，再保留原正文供活动对象按同一顺序消费。
    fn receive_notification(&mut self, frame: &Frame) -> Result<()> {
        if frame.kind == 1 && frame.opcode == pvp::HEART_BEAT
            && self.heartbeats.receive(frame, std::time::Instant::now())
        {
            return Ok(());
        }
        if frame.kind == 2 {
            self.masters.confirm(&frame.body);
        } else if frame.kind == 0 {
            match frame.opcode {
                dungeon::START_MAP | dungeon::START_DEATHTOWER_MAP | party::HOST_INFO => self.masters = Default::default(),
                dungeon::MONSTER_DIED => self.masters.died(Reader::new(&frame.body).u16()?),
                _ => {}
            }
            self.player_data.receive(frame.opcode, &frame.body)?;
            self.notifications.push_back(frame.clone());
        } else if frame.kind == 1
            && (frame.opcode == guild::power::REVIVAL_ASSAULT_PLAYER || friends::is_notice(frame) || mentor::is_reply(frame) || exchange::is_notice(frame) || private_store::is_notice(frame) || matches!(frame.opcode, 93..=95) || pvp::Command::handles(frame.opcode) || matches!(frame.opcode,guild::CALL_GUILD_MEMBERS|guild::CALL_GUILD_MEMBERS_NEXT|guild::CALL_GUILD_ALL_MEMBERS|guild::CALL_GUILD_ALL_MEMBERS_NEXT) && frame.body.first()==Some(&1)
                || (cfg!(debug_assertions)
                    && (matches!(frame.opcode, quest::FINISH_QUEST | quest::SET_QUEST_TRIGGER)
                        || (frame.opcode == SELECT && self.player_data.actor_id.is_some()))
                    && frame.body.first() == Some(&1))
                // 169 与换房一样由战斗队列异步发送。成功和拒绝都要交还本层，解除阶段等待。
                // 32 广播只确定目标生死。44 还要单独交给付款席解除等待和累计个人次数。
                || matches!(frame.opcode, dungeon::USE_COIN | dungeon::SCORE_SCROLL_STATE | dungeon::CARD_SELECT_RIGHT_STATE
                    | dungeon::SELECT_CARD | dungeon::EPLP_COMMAND | dungeon::MOVE_MAP
                    | dungeon::DEATHTOWER_STAGE_COMMAND)
                || (frame.opcode == town::START_GAME
                    && matches!(frame.body.as_slice(), [0, 0x16, 0..=3])))
        {
            self.notifications.push_back(frame.clone());
        }
        Ok(())
    }
    /// 不阻塞窗口网络线程；保留未完成帧，并将读取模式恢复给后续同步命令。
    pub fn poll_notifications(&mut self) -> Result<Vec<Frame>> {
        self.stream.sock.set_nonblocking(true)?;
        let result = (|| -> Result<()> {
            let mut bytes = [0; 16384];
            for _ in 0..256 {
                while let Some(frame) = self.buffered_frame()? {
                    self.receive_notification(&frame)?;
                }
                match self.stream.read(&mut bytes) {
                    Ok(0) if !self.notifications.is_empty() => break,
                    Ok(0) => bail!("channel connection closed"),
                    Ok(count) => self.input.extend_from_slice(&bytes[..count]),
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(error) => return Err(error.into()),
                }
            }
            while let Some(frame) = self.buffered_frame()? {
                self.receive_notification(&frame)?;
            }
            Ok(())
        })();
        self.stream.sock.set_nonblocking(false)?;
        result?;
        Ok(self.take_notifications())
    }
    /// 只取已经解码并写入 player_data 的通知，不读取缓冲里属于下一阶段的新帧。
    pub fn take_notifications(&mut self) -> Vec<Frame> {
        self.notifications.drain(..).collect()
    }
    /// 等待指定响应，绝对截止时间限制通知流造成的无限等待。
    fn wait(&mut self, kind: u8, opcode: u16) -> Result<Frame> {
        self.wait_matching(kind, opcode, |_| Ok(true))
    }
    /// 在同一个响应截止时间内跳过他人的同号通知，仍按收包顺序保留异步帧。
    fn wait_matching(
        &mut self,
        kind: u8,
        opcode: u16,
        matches: impl Fn(&Frame) -> Result<bool>,
    ) -> Result<Frame> {
        self.wait_with_timeout(response_timeout(kind, opcode), |frame| {
            Ok(frame.kind == kind && frame.opcode == opcode && matches(frame)?)
        })
    }
    /// 成功通知与失败应答使用不同编号的请求仍按普通时限等待。
    fn wait_until(&mut self, matches: impl FnMut(&Frame) -> Result<bool>) -> Result<Frame> {
        self.wait_with_timeout(RESPONSE_TIMEOUT, matches)
    }
    /// 同步请求只计算一次绝对截止时间，收到异步通知或半帧都不重新计时。
    fn wait_with_timeout(
        &mut self,
        timeout: Duration,
        mut matches: impl FnMut(&Frame) -> Result<bool>,
    ) -> Result<Frame> {
        #[cfg(all(debug_assertions, not(feature = "packaged")))]
        let timeout = replay_wait(timeout);
        let deadline = std::time::Instant::now() + timeout;
        for _ in 0..1024 {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            ensure!(!remaining.is_zero(), "server response timed out");
            self.stream.sock.set_read_timeout(Some(remaining))?;
            let frame = loop {
                if let Some(frame) = self.buffered_frame()? {
                    break frame;
                }
                let remaining = deadline.saturating_duration_since(std::time::Instant::now());
                ensure!(!remaining.is_zero(), "server response timed out");
                self.stream.sock.set_read_timeout(Some(remaining))?;
                let mut bytes = [0; 16384];
                let count = self.stream.read(&mut bytes)?;
                ensure!(count != 0, "channel connection closed");
                self.input.extend_from_slice(&bytes[..count]);
            };
            let matched = matches(&frame)?;
            // 命令 35、36 的同步答复由 quest 返回。只有未匹配的主动推送才交给 GM 通知路径。
            // 通知 21 等即使是本次等待目标也要更新角色资料并交给界面。
            if !(matched && frame.kind == 1
                && (friends::is_notice(&frame) || exchange::is_notice(&frame) || private_store::is_notice(&frame) || matches!(frame.opcode, quest::SET_QUEST_TRIGGER | quest::FINISH_QUEST)))
            {
                self.receive_notification(&frame)?;
            }
            if matched {
                return Ok(frame);
            }
        }
        bail!("server notification limit exceeded")
    }
    /// 将服务端错误码保留为可展示的失败，不提前改变本地角色列表。
    fn ok(&mut self, opcode: u16) -> Result<Vec<u8>> {
        let f = self.wait(1, opcode)?;
        if f.body.first() != Some(&1) {
            return Err(Rejected {
                opcode,
                code: f.body.get(1).copied().unwrap_or(0),
            }
            .into());
        }
        Ok(f.body)
    }
    /// 查看他人只发请求，目标离线时没有应答，不能阻塞战斗和心跳。
    pub fn inspect_character(&mut self, actor: u16) -> Result<()> {
        let [lo, hi] = actor.to_le_bytes();
        self.send(GET_USERINFO, &[lo, hi, 3])
    }
    /// 主动取得账号的当前角色列表。
    pub fn roster(&mut self) -> Result<Vec<Character>> {
        self.send(GET_USERINFO, &[0, 0, 2])?;
        let roster = parse_roster(&self.wait(0, USERINFO)?.body)?;
        self.options = options::GameOptions::decode(&self.wait(0, options::GAME_OPTION)?.body)?;
        Ok(roster)
    }
    /// 创建成功后等待服务端新列表，失败时不创建本地占位角色。
    pub fn create(&mut self, job: u8, name: &str) -> Result<Vec<Character>> {
        let mut body = vec![job];
        put_string(&mut body, &name_bytes(name)?);
        self.send(CREATE, &body)?;
        self.ok(CREATE)?;
        parse_roster(&self.wait(0, USERINFO)?.body)
    }
    /// 删除必须提交列表序号与完整角色名，成功后等待服务端列表。
    pub fn delete(&mut self, index: u8, name: &str) -> Result<Vec<Character>> {
        let mut body = vec![index];
        put_string(&mut body, &name_bytes(name)?);
        self.send(DELETE, &body)?;
        self.ok(DELETE)?;
        parse_roster(&self.wait(0, USERINFO)?.body)
    }
    /// 离开角色或频道时丢弃旧队伍的待确认控制权，仅保留共享装备类型表。
    fn reset_character(&mut self) {
        let equipment_types = self.player_data.inventory.equipment_types.take();
        self.player_data = Default::default();
        self.player_data.inventory.equipment_types = equipment_types;
        self.masters = Default::default();
        self.notifications.clear();
    }
    /// 取得服务端确认的角色会话，不将选择请求等同为进入城镇成功。
    pub fn select(&mut self, index: u8) -> Result<Vec<u8>> {
        self.reset_character();
        self.send(SELECT, &[index])?;
        let body = self.ok(SELECT)?;
        let selection = town::Selection::parse(&body)?;
        self.player_data.actor_id = Some(selection.actor_id);
        self.player_data.cera = Some(selection.cera);
        for (&kind, &seconds) in &selection.premiums {
            self.player_data.set_premium(kind, seconds);
        }
        self.player_data.fatigue = Some(selection.fatigue);
        Ok(body)
    }
    /// 发送原生七字节入场位置，等待服务端确认自身区域和首次区域列表。
    pub fn enter_town(&mut self, expected: &town::AreaState) -> Result<town::AreaState> {
        self.move_town(&town::PositionUpdate {
            position: expected.position,
            direction: expected.direction,
            speed: 0,
        })?;
        self.confirm_area(expected, true)
    }
    /// Handle_SET_USER_AREA 以两个零字节确认，随后仍须收到本人及区域列表。
    pub fn change_area(&mut self, expected: &town::AreaState) -> Result<town::AreaState> {
        self.send(town::SET_USER_AREA, &expected.request_body())?;
        let ack = self.wait(1, town::SET_USER_AREA)?;
        if ack.body != [0, 0] {
            return Err(Rejected {
                opcode: town::SET_USER_AREA,
                code: ack.body.get(1).copied().unwrap_or_default(),
            }
            .into());
        }
        self.confirm_area(expected, false)
    }
    /// 无参 START_GAME 成功后由通知 27 确认切换。保留单人通知的字段边界。
    pub fn start_game(&mut self) -> Result<()> {
        self.send(town::START_GAME, &[])?;
        self.ok(town::START_GAME)?;
        let frame = self.wait(0, town::WORLD_MAP_NOTIFICATION)?;
        town::WorldMapSelection::parse(&frame.body)?;
        Ok(())
    }
    /// 入场和过门等待同一组区域通知，不能只凭命令应答换图。
    fn confirm_area(
        &mut self,
        expected: &town::AreaState,
        login_gate: bool,
    ) -> Result<town::AreaState> {
        let own = self.wait_matching(0, town::USER_AREA, |frame| {
            Ok(town::AreaState::parse(&frame.body)?.actor_id == expected.actor_id)
        })?;
        let state = town::AreaState::parse(&own.body)?;
        ensure!(&state == expected, "server town entry differs");
        let frame = self.wait(0, town::AREA_USERS)?;
        let others = town::area_users(&frame.body, &state)?;
        ensure!(
            !login_gate || others.is_empty(),
            "login gate contains other players"
        );
        // 区域确认不能替代本机 USERINFO1；旧服务缺失角色数据时交由网络层断开并显示原连接消息。
        ensure!(
            self.player_data.local_details().is_some(),
            "town entry is missing local character details (USERINFO subtype 1) for actor {}; update and restart the connected server",
            state.actor_id
        );
        ensure!(
            self.player_data.skill_info.is_some(),
            "town entry is missing SKILL_INFO (notification 19); update and restart the connected server"
        );
        Ok(state)
    }
    /// 与首次入场共用 SET_USER_POSITION；参考服务端后续移动不回送自身，不能在这里等待入场通知。
    pub fn move_town(&mut self, update: &town::PositionUpdate) -> Result<()> {
        self.send(town::SET_USER_POSITION, &update.body())
    }
    /// 退出当前角色会话，释放租约并重新取得角色列表。
    pub fn return_to_roster(&mut self) -> Result<Vec<Character>> {
        self.send(RETURN, &[])?;
        self.ok(RETURN)?;
        self.reset_character();
        self.roster()
    }
}

#[cfg(test)]
include!("archive_test.rs");
