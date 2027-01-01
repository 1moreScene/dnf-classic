//! Citris2009 入口帧和频道表。入口与游戏命令使用不同的包头及 AES 密钥。
use super::*;
use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use std::{collections::BTreeSet, net::Ipv4Addr};

/// 已认证连接切换频道的项目扩展。复用 TLS 会话，不在客户端保留登录密码。
pub const CHANGE: u16 = u16::MAX - 1;
pub const TOKEN: &[u8; 16] = b"KRDNF60-LOCAL123";
pub const GROUPS: [&str; 12] = [
    "cain", "diregie", "siroco", "prey", "casillas", "hilder", "ruke", "seria", "anton", "roxy",
    "bakal", "ozma",
];
const KEYS: &[u8; 16] = b"20090629 00002\0\0";

#[derive(Debug, Default, Clone, Serialize, PartialEq, Eq)]
pub struct ChannelInfo {
    pub name: String,
    pub group: u8,
    pub number: u8,
}

impl ChannelInfo {
    /// 4236D7 的 CHANNELINFO 前缀，后半部的 NAT 地址由 PeerConfig 消费。
    pub fn read(reader: &mut Reader<'_>) -> Result<Self> {
        reader.take(16)?;
        let name = reader.gbk_string(63)?;
        reader.take(8)?;
        let group = reader.u8()?;
        let number = reader.u8()?;
        reader.u32()?;
        Ok(Self {
            name,
            group,
            number,
        })
    }

    /// A6B3B6 和 B0D0FB 共用的编号格式。
    pub fn title(&self) -> String {
        format!("ch{:02}.{}", self.number, self.name)
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Entry {
    pub number: u8,
    pub capacity: u32,
    pub online: u32,
    pub host: Ipv4Addr,
    pub port: u16,
}

impl Entry {
    /// B0DE1A 以整数百分比大于 95 判满，零容量也不能连接。
    pub fn full(&self) -> bool {
        self.capacity == 0 || u64::from(self.online) * 100 / u64::from(self.capacity) > 95
    }
    /// B0D1E4 取大区最高在线数与七成容量的较大值。
    pub fn status(&self, peak: u32) -> (i32, [u8; 4]) {
        if self.full() {
            return (21360, [240, 0, 255, 255]);
        }
        let base = peak.max((self.capacity as f32 * 0.7) as u32).max(1);
        match u64::from(self.online) * 100 / u64::from(base) {
            0..3 => (21356, [0, 255, 0, 255]),
            3..5 => (21357, [0, 177, 255, 255]),
            5..25 => (21358, [0, 128, 255, 255]),
            _ => (21359, [0, 0, 255, 255]),
        }
    }
}

pub struct Directory {
    pub script: Vec<u8>,
    pub entries: Vec<Entry>,
}

/// 入口请求十字节头，回应额外带成功字节，内嵌的第二个 9 号包同样带成功字节。
fn header(id: u8, size: usize, response: bool) -> Vec<u8> {
    let mut data = vec![0, id];
    data.extend(((10 + usize::from(response) + size) as u32).to_le_bytes());
    data.extend([0; 4]);
    if response {
        data.push(1);
    }
    data
}

/// Hf2009EntranceSession 先补零、加密，再对 10 和 3 的密文做 zlib 压缩。
fn encode(mut data: Vec<u8>, compress: bool) -> Result<Vec<u8>> {
    data.resize(data.len().next_multiple_of(16), 0);
    let aes = Aes128::new(KEYS.into());
    for block in data.as_chunks_mut::<16>().0 {
        aes.encrypt_block(block.into());
    }
    if !compress {
        return Ok(data);
    }
    let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
    z.write_all(&data)?;
    Ok(z.finish()?)
}

/// 解压和解密均限定长度，不把网络声明的解压大小用于直接分配。
fn decode(data: Vec<u8>, key: &Aes128, compressed: bool) -> Result<Vec<u8>> {
    let mut plain = if compressed {
        let mut buffer = Vec::new();
        ZlibDecoder::new(&data[..])
            .take(0x32000)
            .read_to_end(&mut buffer)?;
        buffer
    } else {
        data
    };
    ensure!(
        !plain.is_empty() && plain.len() < 0x32000 && plain.len().is_multiple_of(16),
        "invalid entrance block"
    );
    for block in plain.as_chunks_mut::<16>().0 {
        key.decrypt_block(block.into());
    }
    Ok(plain)
}

/// 大区名、频道名和 IPv4 地址都是固定宽度的以零结尾字段。
fn field(out: &mut Vec<u8>, value: &str, width: usize) -> Result<()> {
    ensure!(value.len() < width, "invalid channel field");
    let end = out.len() + width;
    out.extend(value.as_bytes());
    out.resize(end, 0);
    Ok(())
}

/// BuildHf2009ServerGroups 保留十二个大区的次序，未开放的大区没有可连接条目。
fn groups(group: u8, entries: &[Entry]) -> Result<Vec<u8>> {
    let mut out = (GROUPS.len() as u32).to_le_bytes().to_vec();
    for (i, name) in GROUPS.iter().enumerate() {
        field(&mut out, name, 20)?;
        let items = if usize::from(group) == i {
            entries
        } else {
            &[]
        };
        out.extend((items.len() as u32).to_le_bytes());
        for item in items {
            field(&mut out, &item.number.to_string(), 20)?;
            out.extend(item.capacity.to_le_bytes());
            out.extend(item.online.to_le_bytes());
            field(&mut out, &item.host.to_string(), 16)?;
            out.extend(u32::from(item.port).to_le_bytes());
        }
    }
    out.resize(out.len().next_multiple_of(80), 0);
    Ok(out)
}

/// 固定宽度字段必须以零结束。十进制频道编号与 IPv4 地址共用相同的文本边界。
fn read_field<'a>(reader: &mut Reader<'a>, width: usize) -> Result<&'a str> {
    let bytes = reader.take(width)?;
    let n = bytes
        .iter()
        .position(|&b| b == 0)
        .context("missing channel terminator")?;
    ensure!(
        bytes[n..].iter().all(|&b| b == 0),
        "nonzero channel field padding"
    );
    Ok(std::str::from_utf8(&bytes[..n])?)
}

/// 按 B0DB82…B0E02D 的记录边界读取，拒绝同一大区重复编号。
fn parse_groups(data: &[u8], group: u8) -> Result<Vec<Entry>> {
    let mut r = Reader::new(data);
    ensure!(r.u32()? as usize == GROUPS.len(), "invalid server count");
    let mut result = Vec::new();
    for (i, name) in GROUPS.iter().enumerate() {
        ensure!(read_field(&mut r, 20)? == *name, "unexpected server group");
        let count = r.u32()?;
        let mut seen = BTreeSet::new();
        for _ in 0..count {
            let number = read_field(&mut r, 20)?.parse()?;
            ensure!(seen.insert(number), "duplicate channel");
            let capacity = r.u32()?;
            let online = r.u32()?;
            let host = read_field(&mut r, 16)?.parse()?;
            let port = r.u32()?.try_into()?;
            if i == usize::from(group) {
                result.push(Entry {
                    number,
                    capacity,
                    online,
                    host,
                    port,
                });
            }
        }
    }
    ensure!(
        data.len().is_multiple_of(80)
            && data.len() - r.at < 80
            && data[r.at..].iter().all(|&b| b == 0),
        "invalid group padding"
    );
    Ok(result)
}

/// 已认证的选角阶段允许进入查询。首字节为零进入入口流程，不占游戏命令序号。
pub fn serve(
    stream: &mut (impl Read + Write),
    script: &[u8],
    group: u8,
    entries: &[Entry],
) -> Result<()> {
    for (step, (id, response)) in [(11, 12), (5, 6), (9, 10), (9, 10), (1, 3)]
        .into_iter()
        .enumerate()
    {
        let mut request = [0; 10];
        stream.read_exact(&mut request[usize::from(step == 0)..])?;
        ensure!(
            request[..] == header(id, 0, false),
            "invalid entrance sequence"
        );
        let mut data = Vec::new();
        match step {
            0 => {
                data.extend([0; 4]);
                data.extend(KEYS);
                data.resize(36, 0);
            }
            1 => {
                data.extend([0; 4]);
                data.extend(TOKEN);
                data = encode(data, false)?;
            }
            2 => data = encode(script.to_vec(), true)?,
            3 => {
                data = header(9, 20 * entries.len(), true);
                for item in entries {
                    data.extend(u16::from(item.number).to_le_bytes());
                    data.extend(u16::from(group).to_le_bytes());
                    data.extend(item.online.to_le_bytes());
                    data.extend(item.capacity.to_le_bytes());
                    data.extend([0; 8]);
                }
                data = encode(data, true)?;
            }
            _ => data = encode(groups(group, entries)?, true)?,
        }
        stream.write_all(&header(response, data.len(), true))?;
        stream.write_all(&data)?;
        stream.flush()?;
    }
    Ok(())
}

impl Client {
    /// 选角没有异步街道消息，返回应答及名册全部收齐后才可进入入口协议。
    pub fn channel_directory(&mut self) -> Result<Directory> {
        self.drain_heartbeats()?;
        ensure!(self.input.is_empty(), "pending channel bytes");
        self.stream
            .sock
            .set_read_timeout(Some(Duration::from_secs(5)))?;
        let mut request = |id, reply| -> Result<Vec<u8>> {
            self.stream.write_all(&header(id, 0, false))?;
            self.stream.flush()?;
            let mut head = [0; 11];
            self.stream.read_exact(&mut head)?;
            let len = u32::from_le_bytes(head[2..6].try_into()?) as usize;
            ensure!(
                (11..=MAX_FRAME).contains(&len) && head[..] == header(reply, len - 11, true),
                "invalid entrance response"
            );
            let mut data = vec![0; len - 11];
            self.stream.read_exact(&mut data)?;
            Ok(data)
        };
        let init = request(11, 12)?;
        ensure!(
            init.len() == 36 && init[..4] == [0; 4],
            "invalid entrance key"
        );
        let key = Aes128::new_from_slice(&init[4..20]).unwrap();
        let token = decode(request(5, 6)?, &key, false)?;
        ensure!(
            token.len() == 32 && token[..4] == [0; 4] && &token[4..20] == TOKEN,
            "invalid entrance token"
        );
        let mut script = decode(request(9, 10)?, &key, true)?;
        while script.last() == Some(&0) {
            script.pop();
        }
        let status = decode(request(9, 10)?, &key, true)?;
        let entries = parse_groups(&decode(request(1, 3)?, &key, true)?, self.channel.group)?;
        let mut reader = Reader::new(&status);
        ensure!(
            reader.take(11)? == header(9, entries.len() * 20, true),
            "invalid channel status header"
        );
        for entry in &entries {
            ensure!(
                reader.u16()? == u16::from(entry.number)
                    && reader.u16()? == u16::from(self.channel.group)
                    && reader.u32()? == entry.online
                    && reader.u32()? == entry.capacity
                    && reader.take(8)? == [0; 8],
                "inconsistent channel status"
            );
        }
        reader.padding()?;
        Ok(Directory { script, entries })
    }

    /// 换线只提交入口返回的编号。新频道和中继端点以 CHANNELINFO、LOGIN_OK 为准。
    pub fn change_channel(&mut self, number: u8) -> Result<Vec<Character>> {
        self.send(CHANGE, &[number])?;
        let response = self.ok(CHANGE)?;
        let channel = self.wait(0, 1)?;
        let login = self.ok(LOGIN)?;
        let mut peer = peer_network::PeerConfig::parse(&channel.body, &login)?;
        let mut access = self
            .peer_config
            .take()
            .and_then(|p| p.access)
            .context("missing relay access")?;
        access.ticket = response[1..].try_into()?;
        peer.access = Some(access);
        self.peer_config = Some(peer);
        self.channel = ChannelInfo::read(&mut Reader::new(&channel.body))?;
        ensure!(self.channel.number == number, "channel assignment mismatch");
        self.reset_character();
        self.heartbeats = Default::default();
        self.poll_heartbeat()?;
        self.roster()
    }
}
